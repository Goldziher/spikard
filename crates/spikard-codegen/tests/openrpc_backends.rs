//! The JSON-RPC projects that the back ends generate, and how they answer.
//!
//! The snapshots of the previews are in `tests/fixtures/json_rpc_previews`. After an intended change,
//! rewrite them with `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test openrpc_backends`
//! and review the diff. Those of the guaranteed languages belong to `matrix_snapshots`.
//!
//! `tests/json_rpc` has a script for each language that loads a project and sends it messages. The
//! libraries of the project are stand-ins that refuse only a member named `refused`, so these tests show
//! what the dispatcher does and not what the models reject. A test of `spikard-cli` does the same for Rust, with the real
//! crates.

mod golden;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use golden::{Files, assert_tree, read};
use serde_json::{Value, json};
use spikard_codegen::backend::{Backend, Owner, Preview, Project, PythonModels};
use spikard_codegen::frontend::openrpc;
use spikard_core::ProblemCode;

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

fn spec(name: &str) -> String {
    read(&format!("../../testing_data/openrpc_schemas/{name}"))
}

fn generate(target: Target, document: &str) -> Project {
    let parsed = openrpc::parse(document).expect("a valid document");
    match target {
        Target::Guaranteed(backend) => backend.project(parsed),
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

/// A problem document, which is the same in every language.
fn problem(code: ProblemCode, detail: &str) -> Value {
    json!({
        "type": code.type_uri(),
        "title": code.title(),
        "status": code.status().as_u16(),
        "detail": detail,
        "code": code.as_str()
    })
}

/// The error answer to the call `id`.
fn failure(id: &Value, code: i32, message: &str, data: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message, "data": data } })
}

/// The answer to the call `id` whose params do not fit, with one failure.
fn invalid_params(id: u8, error_type: &str, loc: &[&str], msg: &str) -> Value {
    let mut data = problem(ProblemCode::ValidationError, "1 validation error in request");
    data["errors"] = json!([{ "type": error_type, "loc": loc, "msg": msg }]);
    failure(&json!(id), -32602, "Invalid params", &data)
}

/// The answer for a method that the dispatcher does not run.
fn not_found(id: &Value, message: &str, detail: &str) -> Value {
    let data = problem(ProblemCode::JsonrpcMethodNotFound, detail);
    failure(id, -32601, message, &data)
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

/// `matrix_snapshots` compares the guaranteed languages.
#[test]
fn the_previews_match_their_snapshots() {
    let mut files = Files::new();
    for (name, target) in TARGETS {
        if !matches!(target, Target::Preview(_)) {
            continue;
        }
        for spec_name in SPECS {
            for file in generate(target, &spec(spec_name)).files {
                let path = format!("{name}/{spec_name}/{}.{}.txt", file.name, file.extension);
                assert_eq!(files.insert(path.clone(), file.code), None, "{path} is written twice");
            }
        }
    }
    assert_tree("tests/fixtures/json_rpc_previews", &files);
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
                        {
                            let message = format!("Method not implemented: {method}");
                            not_found(&json!(id), &message, &message)
                        },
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
    let invalid = |id: u8| {
        invalid_params(
            id,
            "type_error",
            &["body"],
            "The method does not accept params of this structure",
        )
    };
    let mut denied = error(&json!(3), -32001, "Denied");
    denied["error"]["data"] = json!({ "reason": "test" });
    let nothing = json!({ "status": 204 });
    let request_problem = problem(
        ProblemCode::JsonrpcInvalidRequest,
        "The message is not a JSON-RPC 2.0 request",
    );
    let invalid_request = failure(&Value::Null, -32600, "Invalid Request", &request_problem);
    let internal = problem(
        ProblemCode::InternalServerError,
        "The server failed to process the request",
    );
    let unknown = not_found(&json!(6), "Method not found", "No method has the name 'unknown'");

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
        (
            call(4, "crash"),
            failure(&json!(4), -32603, "Internal error", &internal),
        ),
        (with(call(5, "note"), json!({ "text": "hi" })), result(5, &Value::Null)),
        (with(call(5, "note"), json!(["hi"])), invalid(5)),
        (json!({ "jsonrpc": "2.0", "method": "note" }), nothing.clone()),
        (json!({ "jsonrpc": "2.0", "method": "unknown" }), nothing.clone()),
        (call(6, "unknown"), unknown),
        (
            json!({ "id": "a", "method": "ping" }),
            failure(&json!("a"), -32600, "Invalid Request", &request_problem),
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
            // The errors that the dispatcher makes, not those of a handler.
            if let Some(-32603..=-32600) = found["error"]["code"].as_i64() {
                let code = found["error"]["data"]["code"].as_str().expect("a code");
                assert!(ProblemCode::from_code(code).is_some(), "{name}: {found}");
            }
        }
    }
}

/// The guaranteed languages answer with what their model reports, the previews with the missing param.
/// Every language names the param.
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
        let refused = ["body", "refused"];
        let ruby = "true (TrueClass) has invalid type for :refused violates constraints (the stand-in)";
        let (answer, expected) = match target {
            Target::Guaranteed(Backend::Ruby) => (&found[0], invalid_params(1, "value_error", &refused, ruby)),
            Target::Guaranteed(_) => (
                &found[0],
                invalid_params(1, "value_error", &refused, "refused by the stand-in"),
            ),
            Target::Preview(_) => (
                &found[1],
                invalid_params(2, "missing", &["body", "text"], "Missing: text"),
            ),
        };
        assert_eq!(answer, &expected, "{name}");
    }
}

/// The stand-ins report the first member of each object below `refused`, as the libraries report nested values.
#[test]
fn a_nested_value_that_the_schema_refuses_is_located_by_every_name() {
    let messages = json!([
        { "jsonrpc": "2.0", "id": 1, "method": "note", "params": { "refused": { "item.count": null } } },
        { "jsonrpc": "2.0", "id": 2, "method": "note", "params": { "refused": { "user": {} } } }
    ]);
    let expected = [
        ("value_error", json!(["body", "refused", "item.count"])),
        ("missing", json!(["body", "refused", "user", "name"])),
    ];
    for (name, target) in TARGETS {
        if !matches!(target, Target::Guaranteed(Backend::Python(_) | Backend::Ruby)) || target.runner().is_none() {
            continue;
        }
        let found = answers(name, target, "nested", &implemented(), &messages, "implemented");
        assert_eq!(found.len(), expected.len(), "{name}");
        for (answer, (error_type, loc)) in found.iter().zip(&expected) {
            let failure = &answer["error"]["data"]["errors"][0];
            assert_eq!(failure["type"], *error_type, "{name}: {answer}");
            assert_eq!(failure["loc"], *loc, "{name}: {answer}");
        }
    }
}

/// msgspec quotes the name of an absent field with backticks, which the name itself can hold.
#[test]
fn a_missing_name_with_a_backtick_is_reported_in_full() {
    let messages = json!([{ "jsonrpc": "2.0", "id": 1, "method": "note", "params": { "refused": "a`b" } }]);
    for (name, target) in TARGETS {
        if !matches!(target, Target::Guaranteed(Backend::Python(_))) {
            continue;
        }
        let found = answers(name, target, "backtick", &implemented(), &messages, "implemented");
        assert_eq!(found.len(), 1, "{name}");
        let failure = &found[0]["error"]["data"]["errors"][0];
        assert_eq!(failure["type"], "missing", "{name}: {found:?}");
        assert_eq!(failure["loc"], json!(["body", "refused", "a`b"]), "{name}: {found:?}");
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
    let text = format!("Method not implemented: {}", method.as_str().expect("text"));
    let expected = json!([not_found(&json!(1), &text, &text)]);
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
