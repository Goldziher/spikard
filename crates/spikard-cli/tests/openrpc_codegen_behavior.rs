//! JSON-RPC projects as `spikard generate jsonrpc` writes them.
//!
//! `openrpc_backends` in `spikard-codegen` runs the projects of the interpreted languages. Rust needs a
//! compiler and the real crates, so it runs here.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage,
    generate_project_from_openrpc,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

const LANGUAGES: [TargetLanguage; 6] = [
    TargetLanguage::Python,
    TargetLanguage::TypeScript,
    TargetLanguage::Rust,
    TargetLanguage::Ruby,
    TargetLanguage::Php,
    TargetLanguage::Elixir,
];

const YAML: &str = r#"
openrpc: "1.3.2"
info:
  title: "Test API"
  version: "0.1.0"
methods:
  - name: "math.add"
    params:
      - name: "x"
        required: true
        schema:
          type: integer
      - name: "y"
        required: true
        schema:
          type: integer
      - name: "user"
        schema:
          type: object
          required: ["name"]
          properties:
            name:
              type: string
    result:
      name: "sum"
      schema:
        type: integer
"#;

/// The same document as [`YAML`].
const JSON: &str = r#"{
  "openrpc": "1.3.2",
  "info": { "title": "Test API", "version": "0.1.0" },
  "methods": [
    {
      "name": "math.add",
      "params": [
        { "name": "x", "required": true, "schema": { "type": "integer" } },
        { "name": "y", "required": true, "schema": { "type": "integer" } },
        {
          "name": "user",
          "schema": { "type": "object", "required": ["name"], "properties": { "name": { "type": "string" } } }
        }
      ],
      "result": { "name": "sum", "schema": { "type": "integer" } }
    }
  ]
}"#;

/// Appended to the Rust project of [`YAML`].
const RUST_TESTS: &str = r#"
#[cfg(test)]
mod tests {
    use super::api::{handlers::ApiHandlers, models, routes};
    use routes::{Handlers, JsonRpcError, dispatch};
    use serde_json::{Value, json};

    struct Adder;

    impl Handlers for Adder {
        async fn math_add(&self, params: models::MathAddParams) -> Result<i64, JsonRpcError> {
            if params.x < 0 {
                return Err(JsonRpcError::new(-32001, "Negative").with_data(json!({ "x": params.x })));
            }
            Ok(params.x + params.y)
        }
    }

    fn call(params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "math.add", "params": params })
    }

    fn failure(id: Value, code: i32, message: &str) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
    }

    /// Takes the problem document out of an error answer and checks that its code is registered.
    fn without_problem(answer: Option<Value>, code: &str) -> Option<Value> {
        let mut answer = answer?;
        let problem = answer["error"].as_object_mut()?.remove("data")?;
        assert_eq!(problem["code"], code, "{problem}");
        assert!(spikard::ProblemCode::from_code(code).is_some(), "{code}");
        Some(answer)
    }

    #[tokio::test]
    async fn a_method_without_an_implementation_answers_with_an_error() {
        assert_eq!(
            without_problem(
                dispatch(&ApiHandlers, &call(json!({ "x": 1, "y": 2 }))).await,
                "jsonrpc_method_not_found"
            ),
            Some(failure(json!(1), -32601, "Method not implemented: math.add"))
        );
    }

    #[tokio::test]
    async fn params_come_by_name_or_by_position() {
        let expected = json!({ "jsonrpc": "2.0", "id": 1, "result": 3 });
        for params in [json!({ "x": 1, "y": 2 }), json!([1, 2])] {
            assert_eq!(dispatch(&Adder, &call(params)).await, Some(expected.clone()));
        }
    }

    #[tokio::test]
    async fn params_that_do_not_fit_the_schema_are_refused() {
        for params in [json!({ "x": 1 }), json!([1]), json!([1, 2, 3]), json!(["1", 2]), json!(1), json!(null)] {
            let answer = dispatch(&Adder, &call(params.clone())).await.expect("an answer");
            assert_eq!(answer["error"]["code"], -32602, "{params}: {answer}");
            assert_eq!(answer["error"]["message"], "Invalid params", "{params}: {answer}");
            let problem = &answer["error"]["data"];
            assert_eq!(
                problem["type"], "https://goldziher.github.io/spikard/errors/validation-error",
                "{params}: {answer}"
            );
            assert_eq!(problem["title"], "Request Validation Failed", "{params}: {answer}");
            assert_eq!(problem["status"], 422, "{params}: {answer}");
            assert!(problem["detail"].is_string(), "{params}: {answer}");
            assert_eq!(problem["code"], "validation_error", "{params}: {answer}");
            assert_eq!(problem["errors"][0]["loc"][0], "body", "{params}: {answer}");
        }
    }

    #[tokio::test]
    async fn the_problem_names_the_param_that_failed() {
        for (params, name) in [
            (json!({ "x": 1 }), "y"),
            (json!([1]), "y"),
            (json!(["1", 2]), "x"),
            (json!({ "x": 1, "y": "2" }), "y"),
        ] {
            let answer = dispatch(&Adder, &call(params.clone())).await.expect("an answer");
            let loc = &answer["error"]["data"]["errors"][0]["loc"];
            assert_eq!(*loc, json!(["body", name]), "{params}: {answer}");
        }
        for user in [json!({}), json!({ "name": 1 })] {
            let params = json!({ "x": 1, "y": 2, "user": user });
            let answer = dispatch(&Adder, &call(params.clone())).await.expect("an answer");
            let loc = &answer["error"]["data"]["errors"][0]["loc"];
            assert_eq!(*loc, json!(["body", "user", "name"]), "{params}: {answer}");
        }
    }

    #[tokio::test]
    async fn a_handler_chooses_its_error() {
        let mut expected = failure(json!(1), -32001, "Negative");
        expected["error"]["data"] = json!({ "x": -1 });
        assert_eq!(dispatch(&Adder, &call(json!([-1, 2]))).await, Some(expected));
    }

    #[tokio::test]
    async fn notifications_get_no_answer() {
        let mut notification = call(json!([1, 2]));
        notification.as_object_mut().expect("an object").remove("id");
        assert_eq!(dispatch(&Adder, &notification).await, None);
        assert_eq!(dispatch(&Adder, &json!([notification])).await, None);
    }

    #[tokio::test]
    async fn the_envelope_is_checked() {
        let invalid = failure(Value::Null, -32600, "Invalid Request");
        for message in [json!(1), json!([]), json!({ "jsonrpc": "2.0", "id": true, "method": "math.add" })] {
            let answer = without_problem(dispatch(&Adder, &message).await, "jsonrpc_invalid_request");
            assert_eq!(answer, Some(invalid.clone()), "{message}");
        }
        assert_eq!(
            without_problem(
                dispatch(&Adder, &json!({ "id": "a", "method": "math.add" })).await,
                "jsonrpc_invalid_request"
            ),
            Some(failure(json!("a"), -32600, "Invalid Request"))
        );
        assert_eq!(
            without_problem(
                dispatch(&Adder, &json!({ "jsonrpc": "2.0", "id": 2, "method": "nope" })).await,
                "jsonrpc_method_not_found"
            ),
            Some(failure(json!(2), -32601, "Method not found"))
        );
    }

    #[test]
    fn the_application_takes_the_handlers() {
        assert!(super::api::build_app(Adder).is_ok());
        assert!(super::api::build_app(ApiHandlers).is_ok());
    }
}
"#;

/// Appended to the routes of the Rust project of [`YAML`], the only module that can reach `written`.
const RUST_LOG_TEST: &str = r#"
#[cfg(test)]
mod log_tests {
    use super::written;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    struct Broken;

    impl serde::Serialize for Broken {
        fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("broken result"))
        }
    }

    #[derive(Clone, Default)]
    struct Events(Arc<Mutex<Vec<String>>>);

    struct Text(String);

    impl Visit for Text {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.0.push_str(&format!("{}={value:?};", field.name()));
        }
    }

    impl Subscriber for Events {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }

        fn record(&self, _: &Id, _: &Record<'_>) {}

        fn record_follows_from(&self, _: &Id, _: &Id) {}

        fn event(&self, event: &Event<'_>) {
            let mut text = Text(String::new());
            event.record(&mut text);
            self.0.lock().expect("events").push(text.0);
        }

        fn enter(&self, _: &Id) {}

        fn exit(&self, _: &Id) {}
    }

    #[test]
    fn a_result_that_cannot_be_serialized_is_logged_once_with_its_cause() {
        let events = Events::default();
        let outcome = tracing::subscriber::with_default(events.clone(), || written("math.add", &Broken));

        let error = outcome.expect_err("an error");
        assert_eq!((error.code, error.message.as_str()), (-32603, "Internal error"));
        let data = error.data.expect("a problem document");
        assert_eq!(data["code"], "internal_server_error");
        assert!(!data.to_string().contains("broken result"), "{data}");

        let events = events.0.lock().expect("events");
        assert_eq!(events.len(), 1, "{events:?}");
        assert!(events[0].contains("broken result"), "{events:?}");
    }
}
"#;

fn testing_data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data")
        .join(name)
}

fn write_project(language: TargetLanguage, schema_path: PathBuf, output: &Path) -> Vec<PathBuf> {
    let outcome = CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::OpenRpc,
        target: CodegenTargetKind::JsonRpcHandlers {
            language,
            output: output.to_path_buf(),
        },
        dto: None,
    })
    .expect("generation should succeed");
    match outcome {
        CodegenOutcome::Files(files) => files.into_iter().map(|file| file.path).collect(),
        CodegenOutcome::InMemory(_) => panic!("expected file output"),
    }
}

/// The files of a Rust project as one source text.
fn as_one_library(directory: &Path) -> String {
    let read = |name: &str| fs::read_to_string(directory.join(name)).expect("a generated file");
    let mut module = read("mod.rs");
    for name in ["handlers", "models", "routes"] {
        let declaration = format!("pub mod {name};");
        assert!(module.contains(&declaration), "{module}");
        module = module.replace(
            &declaration,
            &format!("pub mod {name} {{\n{}\n}}", read(&format!("{name}.rs"))),
        );
    }
    format!("pub mod api {{\n{module}\n}}\n")
}

fn assert_project_passes(language: TargetLanguage) {
    for schema in [
        "schemas/user-api.openrpc.json",
        "openrpc_schemas/calculator.json",
        "openrpc_schemas/user_service.json",
    ] {
        let dir = tempdir().expect("temp dir");
        let output = dir.path().join("rpc");
        write_project(language, testing_data(schema), &output);
        QualityValidator::new(language)
            .check_project(&output)
            .unwrap_or_else(|error| panic!("{language:?} {schema}: {error}"));
    }
}

#[test]
fn python_projects_fit_together() {
    assert_project_passes(TargetLanguage::Python);
}

#[test]
fn typescript_projects_fit_together() {
    assert_project_passes(TargetLanguage::TypeScript);
}

#[test]
fn rust_projects_fit_together() {
    assert_project_passes(TargetLanguage::Rust);
}

#[test]
fn ruby_projects_fit_together() {
    assert_project_passes(TargetLanguage::Ruby);
}

#[test]
fn elixir_projects_fit_together() {
    assert_project_passes(TargetLanguage::Elixir);
}

#[test]
fn a_rust_project_answers_calls() {
    let dir = tempdir().expect("temp dir");
    let schema = dir.path().join("openrpc.yaml");
    fs::write(&schema, YAML).expect("write schema");
    let output = dir.path().join("rpc");
    write_project(TargetLanguage::Rust, schema, &output);
    let routes = output.join("routes.rs");
    let code = fs::read_to_string(&routes).expect("the routes");
    fs::write(&routes, code + RUST_LOG_TEST).expect("write the routes");
    let library = as_one_library(&output) + RUST_TESTS;
    QualityValidator::new(TargetLanguage::Rust)
        .run_rust_tests(&library)
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn json_and_yaml_give_the_same_project() {
    let dir = tempdir().expect("temp dir");
    let (yaml, json) = (dir.path().join("openrpc.yaml"), dir.path().join("openrpc.json"));
    fs::write(&yaml, YAML).expect("write schema");
    fs::write(&json, JSON).expect("write schema");
    for language in LANGUAGES {
        assert_eq!(
            generate_project_from_openrpc(&yaml, language).expect("YAML"),
            generate_project_from_openrpc(&json, language).expect("JSON"),
            "{language:?}"
        );
    }
}

#[test]
fn an_unsupported_version_is_an_error_that_names_the_file() {
    let dir = tempdir().expect("temp dir");
    let schema = dir.path().join("openrpc.json");
    fs::write(&schema, JSON.replace("1.3.2", "2.0.0")).expect("write schema");
    let error = generate_project_from_openrpc(&schema, TargetLanguage::Python).expect_err("version 2");
    assert!(error.to_string().contains("openrpc.json"), "{error}");
    assert!(format!("{error:#}").contains("OpenRPC 2.0.0"), "{error:#}");
}

#[test]
fn the_engine_creates_the_output_directory() {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("nested").join("rpc");
    let files = write_project(
        TargetLanguage::Python,
        testing_data("openrpc_schemas/calculator.json"),
        &output,
    );
    assert_eq!(
        files,
        ["__init__.py", "models.py", "routes.py", "handlers.py"].map(|name| output.join(name))
    );
    for file in files {
        assert!(file.is_file(), "{}", file.display());
    }
}
