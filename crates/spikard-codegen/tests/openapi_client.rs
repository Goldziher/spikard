//! The typed client and the tests that call the generated application through it.
//!
//! `openapi_backends` compares complete files. This states what holds for every document.

use serde_json::{Value, json};
use spikard_codegen::backend::{Backend, Owner, Project};
use spikard_codegen::frontend::openapi;

/// A document with these paths and component schemas.
fn project(backend: Backend, paths: &Value, schemas: &Value) -> Project {
    let document = json!({
        "openapi": "3.1.0",
        "info": { "title": "Test", "version": "1" },
        "paths": paths,
        "components": { "schemas": schemas }
    });
    let parsed = openapi::parse(&document.to_string()).expect("a valid document");
    backend.project(parsed).expect("a generated project")
}

fn file<'a>(project: &'a Project, name: &str) -> &'a str {
    let file = project.files.iter().find(|file| file.name == name);
    &file.unwrap_or_else(|| panic!("no file {name}")).code
}

/// The file with the tests of the generated application.
fn scaffold(backend: Backend, project: &Project) -> &str {
    file(
        project,
        if backend == Backend::Rust {
            "tests"
        } else {
            "operations"
        },
    )
}

fn messages(project: &Project) -> Vec<&str> {
    let diagnostics = project.diagnostics.iter();
    diagnostics.map(|diagnostic| diagnostic.message.as_str()).collect()
}

fn assert_contains(source: &str, line: &str) {
    assert!(source.contains(line), "`{line}` is not in\n{source}");
}

fn operation(id: &str) -> Value {
    json!({ "operationId": id, "responses": { "204": { "description": "Done" } } })
}

#[test]
fn every_operation_has_a_method_and_a_test() {
    let paths = json!({ "/notes": { "get": operation("listNotes"), "post": operation("addNote") } });
    for (backend, method, test) in [
        (Backend::Rust, "pub async fn ", "async fn "),
        (Backend::TypeScript, "  async ", "test(\""),
    ] {
        let project = project(backend, &paths, &json!({}));
        let names = if backend == Backend::Rust {
            ["list_notes", "add_note"]
        } else {
            ["listNotes", "addNote"]
        };
        for name in names {
            assert_contains(file(&project, "client"), &format!("{method}{name}("));
            assert_contains(scaffold(backend, &project), &format!("{test}{name}"));
        }
        assert_eq!(messages(&project), Vec::<&str>::new());
        for file in &project.files {
            let owner = if file.name == "handlers" {
                Owner::User
            } else {
                Owner::Generator
            };
            assert_eq!(file.owner, owner, "{}", file.name);
        }
    }
}

/// `vitest` collects only names like this one.
#[test]
fn the_test_runner_finds_the_tests() {
    let typescript = project(Backend::TypeScript, &json!({}), &json!({}));
    let tests = typescript.files.iter().find(|file| file.name == "operations");
    assert_eq!(tests.map(|file| file.extension), Some("test.ts"));
    let rust = project(Backend::Rust, &json!({}), &json!({}));
    assert_contains(file(&rust, "mod"), "#[cfg(test)]\nmod tests;\n");
}

#[test]
fn a_handler_stub_gives_a_typed_error() {
    let paths = json!({ "/notes": { "get": operation("listNotes") } });
    for (backend, definition, stub) in [
        (
            Backend::Rust,
            "impl From<NotImplemented> for HandlerResult {",
            "NotImplemented::new(\"listNotes\").into()",
        ),
        (
            Backend::TypeScript,
            "export class NotImplementedError extends Error {",
            "throw new NotImplementedError(\"listNotes\");",
        ),
    ] {
        let project = project(backend, &paths, &json!({}));
        assert_contains(file(&project, "routes"), definition);
        assert_contains(file(&project, "handlers"), stub);
        assert!(!file(&project, "handlers").contains("TODO"));
    }
}

/// A stub answers 501 or 500, so no test may accept these, even if the document has them.
#[test]
fn a_test_accepts_success_and_refusals_that_depend_on_the_data() {
    let with = |statuses: &[&str]| {
        let mut operation = operation("getNote");
        operation["responses"] = statuses
            .iter()
            .map(|status| ((*status).to_owned(), json!({ "description": "Answer" })))
            .collect::<serde_json::Map<_, _>>()
            .into();
        json!({ "/notes": { "get": operation } })
    };
    for (statuses, rust, typescript) in [
        (
            &["200", "400", "404", "501"][..],
            "matches!(answer.status(), 200..=399 | 404)",
            "(status >= 200 && status < 400) || status === 404)",
        ),
        (
            &["default"][..],
            "matches!(answer.status(), 200..=399)",
            "=> status >= 200 && status < 400)",
        ),
        (
            &["401"][..],
            "matches!(answer.status(), 200..=499)",
            "=> status >= 200 && status < 500)",
        ),
    ] {
        for (backend, line) in [(Backend::Rust, rust), (Backend::TypeScript, typescript)] {
            assert_contains(scaffold(backend, &project(backend, &with(statuses), &json!({}))), line);
        }
    }
}

#[test]
fn an_answer_is_matched_by_status_then_class_then_default() {
    let paths = json!({ "/notes": { "get": { "operationId": "getNote", "responses": {
        "default": { "description": "Other" },
        "4XX": { "description": "Refused", "content": { "text/plain": {} } },
        "404": { "description": "Missing" }
    } } } });
    let rust = project(Backend::Rust, &paths, &json!({}));
    assert_contains(
        file(&rust, "client"),
        "            404 => Ok(GetNoteResponse::Status404),
            status @ 400..=499 => Ok(GetNoteResponse::Status4xx { status, body: answer.into_body() }),
            status => Ok(GetNoteResponse::Default { status }),
",
    );
    let typescript = project(Backend::TypeScript, &paths, &json!({}));
    assert_contains(
        file(&typescript, "client"),
        "    if (status === 404) {
      return { kind: \"404\", status: 404 };
    }
    if (status >= 400 && status <= 499) {
      return { kind: \"4XX\", status, body: answer.body };
    }
    return { kind: \"default\", status };
",
    );
}

#[test]
fn names_of_the_document_do_not_clash_with_those_of_the_client() {
    let paths = json!({ "/{body}": {
        "parameters": [{ "name": "body", "in": "path", "required": true, "schema": { "type": "string" } }],
        "get": operation("new"),
        "post": {
            "operationId": "constructor",
            "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "string" } } } },
            "responses": { "204": { "description": "Done" } }
        },
        "put": operation("connect")
    } });
    let rust = project(Backend::Rust, &paths, &json!({}));
    for line in [
        "pub async fn new2(",
        "pub async fn connect2(",
        "    pub body2: String,\n    pub body: String,\n",
    ] {
        assert_contains(file(&rust, "client"), line);
    }
    let typescript = project(Backend::TypeScript, &paths, &json!({}));
    for line in ["async constructor_(", "  body2: string;\n  body: string;\n"] {
        assert_contains(file(&typescript, "client"), line);
    }
}

#[test]
fn a_parameter_is_written_where_the_document_says() {
    let parameter = |name: &str, location: &str| json!({ "name": name, "in": location, "required": location == "path", "schema": { "type": "string" } });
    let mut get = operation("getNote");
    get["parameters"] = json!([
        parameter("id", "path"),
        parameter("page-size", "query"),
        parameter("X-Trace", "header"),
        parameter("session", "cookie")
    ]);
    let paths = json!({ "/a b/{id}/x": { "get": get } });
    let rust = project(Backend::Rust, &paths, &json!({}));
    for line in [
        "call.path.push_str(\"/a%20b/\");\n        call.segment(\"id\", &input.id)?;\n        call.path.push_str(\"/x\");",
        "call.query(\"page-size\", &input.page_size)?;",
        "call.header(\"X-Trace\", &input.x_trace)?;",
        "call.cookie(\"session\", &input.session)?;",
    ] {
        assert_contains(file(&rust, "client"), line);
    }
    let typescript = project(Backend::TypeScript, &paths, &json!({}));
    for line in [
        "path: [\"/a%20b/\", segment(\"id\", input.id), \"/x\"],",
        "query: [[\"page-size\", input.pageSize]],",
        "headers: [[\"X-Trace\", input.xTrace]],",
        "cookies: [[\"session\", input.session]],",
    ] {
        assert_contains(file(&typescript, "client"), line);
    }
}

#[test]
fn the_requests_hold_examples_or_values_that_fit() {
    let paths = json!({ "/notes/{id}": { "post": {
        "operationId": "addNote",
        "parameters": [
            { "name": "id", "in": "path", "required": true, "schema": { "type": "integer", "minimum": 5 } },
            { "name": "sort", "in": "query", "schema": { "type": "string" } }
        ],
        "requestBody": { "required": true, "content": { "application/json": {
            "schema": { "$ref": "#/components/schemas/Note" },
            "example": { "text": "Milk" }
        } } },
        "responses": { "204": { "description": "Done" } }
    } } });
    let schemas = json!({ "Note": { "type": "object", "required": ["text"], "properties": {
        "text": { "type": "string" }
    } } });
    let rust = project(Backend::Rust, &paths, &schemas);
    assert_contains(
        scaffold(Backend::Rust, &rust),
        "        id: sample(\"5\"),\n        sort: None,\n        body: sample(\"{\\\"text\\\":\\\"Milk\\\"}\"),\n",
    );
    let typescript = project(Backend::TypeScript, &paths, &schemas);
    assert_contains(
        scaffold(Backend::TypeScript, &typescript),
        "    id: 5,\n    body: JSON.parse(\"{\\\"text\\\":\\\"Milk\\\"}\"),\n",
    );
}

#[test]
fn an_operation_without_a_derivable_request_has_a_method_but_no_test() {
    let mut get = operation("getNote");
    get["parameters"] = json!([{
        "name": "id", "in": "path", "required": true, "schema": { "type": "string", "pattern": "^(?!x)\\w+$" }
    }]);
    let paths = json!({ "/notes/{id}": { "get": get } });
    let expected = "the test scaffold does not call this operation: no value for the path `id` could be derived, so \
                    the document needs an example";
    for (backend, method) in [(Backend::Rust, "fn get_note("), (Backend::TypeScript, "async getNote(")] {
        let project = project(backend, &paths, &json!({}));
        assert_contains(file(&project, "client"), method);
        assert!(!scaffold(backend, &project).contains(if backend == Backend::Rust {
            "get_note"
        } else {
            "getNote"
        }));
        assert_eq!(messages(&project), [expected], "{backend:?}");
        assert_eq!(project.diagnostics[0].pointer, "/paths/~1notes~1{id}/get");
    }
}

#[test]
fn an_operation_the_client_cannot_call_is_reported() {
    let body = json!({ "required": true, "content": { "application/json": { "schema": { "type": "string" } } } });
    let mut search = operation("search");
    search["requestBody"] = body;
    let paths = json!({ "/search": { "get": search }, "/notes/{id}": { "get": operation("getNote") } });
    let missing = "the client cannot call this operation: the path placeholder `id` has no parameter";
    let bodiless = "the client cannot call this operation: it cannot send the body";
    let rust = project(Backend::Rust, &paths, &json!({}));
    assert!(messages(&rust).contains(&missing));
    assert!(!messages(&rust).contains(&bodiless));
    assert_contains(file(&rust, "client"), "pub async fn search(");
    assert!(!file(&rust, "client").contains("fn get_note("));
    // `fetch` refuses a body for `GET`.
    let typescript = project(Backend::TypeScript, &paths, &json!({}));
    assert!(messages(&typescript).contains(&missing));
    assert!(messages(&typescript).contains(&bodiless));
    assert!(!file(&typescript, "client").contains("async search("));
}

#[test]
fn a_sketch_has_no_client() {
    let document = json!({
        "openapi": "3.1.0",
        "info": { "title": "Test", "version": "1" },
        "paths": { "/notes/{id}": { "get": operation("getNote") } }
    });
    for backend in [Backend::Rust, Backend::TypeScript] {
        let generated = backend
            .generate(openapi::parse(&document.to_string()).expect("a valid document"))
            .expect("generated code");
        assert!(!generated.code.contains("Client"), "{}", generated.code);
        let client = |message: &str| message.contains("client");
        assert!(
            !generated
                .diagnostics
                .iter()
                .any(|diagnostic| client(&diagnostic.message))
        );
    }
}
