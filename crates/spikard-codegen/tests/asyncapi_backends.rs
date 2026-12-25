//! The files each back end generates for the channels of an `AsyncAPI` document.
//!
//! `matrix_snapshots` compares the whole files with their snapshots.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use spikard_codegen::backend::{Backend, Owner, Project, PythonModels};
use spikard_codegen::frontend::asyncapi;

/// The documents with WebSocket channels and with server-sent events, and their number of channels.
const SPECS: [(&str, usize); 2] = [("websocket_chat.json", 3), ("sse_events.yaml", 5)];
const PLANNED: &str = "package has no `app.websocket` and no `app.sse` yet";

const fn label(backend: Backend) -> &'static str {
    match backend {
        Backend::Rust => "rust",
        Backend::Python(PythonModels::Dataclass) => "python_dataclass",
        Backend::Python(PythonModels::Msgspec) => "python_msgspec",
        Backend::TypeScript => "typescript",
        Backend::Ruby => "ruby",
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
    read(&package_file(&format!("../../testing_data/asyncapi_schemas/{name}")))
}

fn project(backend: Backend, document: &str) -> Project {
    let parsed = asyncapi::parse(document).expect("a valid document");
    backend
        .project(parsed)
        .unwrap_or_else(|error| panic!("{}: {error}", label(backend)))
}

/// The code of the file `name`.
fn file<'a>(project: &'a Project, name: &str) -> &'a str {
    project
        .files
        .iter()
        .find(|file| file.name == name)
        .map(|file| file.code.as_str())
        .unwrap_or_else(|| panic!("no file {name}"))
}

/// The file with the tests.
fn scaffold(project: &Project) -> &str {
    &project.files.last().expect("a file").code
}

fn messages(project: &Project) -> Vec<&str> {
    project
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .filter(|message| !message.contains(PLANNED))
        .collect()
}

/// A document whose only server has `protocol`.
fn document(protocol: &str, channels: &Value) -> Value {
    json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Test", "version": "1" },
        "servers": { "main": { "host": "example.com", "protocol": protocol } },
        "channels": channels
    })
}

fn channel(address: &str, payload: &Value) -> Value {
    json!({ "address": address, "messages": { "note": { "payload": payload } } })
}

#[test]
fn every_channel_has_a_member_a_route_and_a_test() {
    for (name, count) in SPECS {
        let is_socket = name == "websocket_chat.json";
        for backend in Backend::ALL {
            let project = project(backend, &spec(name));
            let (member, route, test) = match (backend, is_socket) {
                (Backend::Rust, true) => (
                    "(&self, message: Value) -> impl Future",
                    "app.websocket_with_schemas(",
                    "#[tokio::test]",
                ),
                (Backend::Rust, false) => ("(&self) -> impl Future", "app.sse_with_schema(", "#[tokio::test]"),
                (Backend::Python(_), true) => ("(self, socket: WebSocket)", "app.websocket(", "\ndef test_"),
                (Backend::Python(_), false) => ("(self, stream: SseContext)", "app.sse(", "\ndef test_"),
                (Backend::TypeScript, true) => ("(socket: WebSocketConnection)", "app.websocket(", "\ntest("),
                (Backend::TypeScript, false) => ("(stream: SseContext)", "app.sse(", "\ntest("),
                (Backend::Ruby, true) => ("{ |socket| api_handlers.", "app.websocket(", "\n  it \""),
                (Backend::Ruby, false) => ("{ |stream| api_handlers.", "app.sse(", "\n  it \""),
            };
            let routes = file(&project, "routes");
            assert_eq!(routes.matches(member).count(), count, "{backend:?}\n{routes}");
            assert_eq!(routes.matches(route).count(), count, "{backend:?}\n{routes}");
            let tests = scaffold(&project);
            assert_eq!(tests.matches(test).count(), count, "{backend:?}\n{tests}");
            assert!(!tests.contains("so it has no"), "{backend:?}\n{tests}");
        }
    }
}

#[test]
fn only_the_handlers_belong_to_the_user() {
    for backend in Backend::ALL {
        let project = project(backend, &spec("websocket_chat.json"));
        let owned: Vec<_> = project
            .files
            .iter()
            .filter(|file| file.owner == Owner::User)
            .map(|file| file.name)
            .collect();
        assert_eq!(owned, ["handlers"], "{backend:?}");
    }
}

#[test]
fn a_package_without_the_interface_is_reported() {
    for backend in Backend::ALL {
        let found = project(backend, &spec("sse_events.yaml"))
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.message.contains(PLANNED))
            .count();
        assert_eq!(found, usize::from(backend != Backend::Rust), "{backend:?}");
    }
}

#[test]
fn a_single_file_reports_every_channel() {
    let parsed = asyncapi::parse(&spec("websocket_chat.json")).expect("a valid document");
    let generated = Backend::Rust.generate(parsed).expect("code");
    let found = generated
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.message == "a single file has no code for a channel")
        .count();
    assert_eq!(found, 3);
}

#[test]
fn rust_code_has_valid_syntax() {
    let hostile = document(
        "ws",
        &json!({
            "a\"); panic!(\"": channel("/x\"\n*/{id}", &json!({ "type": "string" })),
            "timeout": channel("/y", &json!({ "type": "object", "properties": { "fn": { "type": "integer" } } })),
            "Handlers": channel("/z", &json!({ "const": "\"#" }))
        }),
    )
    .to_string();
    let sources = SPECS.iter().map(|(name, _)| spec(name)).chain([hostile]);
    for source in sources {
        for file in project(Backend::Rust, &source).files {
            if let Err(error) = syn::parse_file(&file.code) {
                panic!("{}: {error}\n{}", file.name, file.code);
            }
        }
    }
}

#[test]
fn hostile_text_is_escaped_in_every_language() {
    let address = "/say\"\nevil()";
    let mut source = document(
        "ws",
        &json!({ "a\"\nevil()": {
            "address": address,
            "description": "ends \"\"\" and */ here",
            "messages": { "ask\"\nevil()": { "payload": { "type": "string" } } }
        } }),
    );
    source["info"]["title"] = json!("Test\nevil()");
    for backend in Backend::ALL {
        let project = project(backend, &source.to_string());
        let literal = r#""/say\"\nevil()""#;
        for code in [file(&project, "routes"), scaffold(&project)] {
            assert!(code.contains(literal), "{backend:?}\n{code}");
        }
        for file in &project.files {
            let code = &file.code;
            let is_code = |line: &str| line.trim_start().starts_with("evil()");
            assert!(!code.lines().any(is_code), "{backend:?} {}\n{code}", file.name);
            let terminator = match backend {
                Backend::Python(_) => "ends \"\"\"",
                Backend::TypeScript => "and */",
                Backend::Rust | Backend::Ruby => continue,
            };
            assert!(!code.contains(terminator), "{backend:?} {}\n{code}", file.name);
        }
    }
}

#[test]
fn the_model_of_a_message_is_named_in_its_documentation() {
    let mut source = document(
        "ws",
        &json!({ "chat": channel("/chat", &json!({ "$ref": "#/components/schemas/Remark" })) }),
    );
    source["components"] = json!({ "schemas": {
        "Remark": { "type": "object", "properties": { "text": { "type": "string" } } }
    } });
    for backend in Backend::ALL {
        let project = project(backend, &source.to_string());
        let (name, label) = match backend {
            Backend::Rust => ("routes", "/// - `note`, which is a [`models::Remark`]"),
            Backend::Python(_) => ("routes", "# note (models.Remark)"),
            Backend::TypeScript => ("routes", "// A client sends the message note, a models.Remark."),
            Backend::Ruby => ("handlers", "# A client sends the message note, a Remark."),
        };
        let code = file(&project, name);
        assert!(code.contains(label), "{backend:?}\n{code}");
    }
}

#[test]
fn a_refused_message_fails_the_generated_test() {
    // The runtime's answer to a refused message fits this payload, which requires nothing.
    let payload = json!({ "type": "object", "properties": { "text": { "type": "string" } } });
    let answering = document("ws", &json!({ "chat": channel("/chat", &payload) }));
    let mut receiving = answering.clone();
    receiving["operations"] = json!({
        "onNote": { "action": "receive", "channel": { "$ref": "#/channels/chat" } }
    });
    for backend in Backend::ALL {
        let (refusal, comparison, silence) = match backend {
            Backend::Rust => (
                r#"let refusal = "https://goldziher.github.io/spikard/errors/validation-error";"#,
                r#"assert_ne!(answer["type"], refusal,"#,
                "assert!(refusal.is_err(),",
            ),
            Backend::Python(_) => (
                r#"REFUSAL = "https://goldziher.github.io/spikard/errors/validation-error""#,
                "assert REFUSAL not in socket.receive_text(),",
                "with pytest.raises(TimeoutError):",
            ),
            Backend::TypeScript => (
                r#"const REFUSAL = "https://goldziher.github.io/spikard/errors/validation-error";"#,
                "expect(await socket.receiveText()).not.toContain(REFUSAL);",
                "expect(await Promise.race([socket.receiveText(), quiet])).toBeUndefined();",
            ),
            Backend::Ruby => (
                r#"REFUSAL = "https://goldziher.github.io/spikard/errors/validation-error""#,
                "expect(socket.receive_text).not_to include(REFUSAL)",
                "Timeout.timeout(QUIET) { socket.receive_text } }.to raise_error(Timeout::Error)",
            ),
        };
        let answered = project(backend, &answering.to_string());
        let code = scaffold(&answered);
        assert!(
            code.contains(refusal) && code.contains(comparison),
            "{backend:?}\n{code}"
        );
        assert!(!code.contains(silence), "{backend:?}\n{code}");

        let received = project(backend, &receiving.to_string());
        let code = scaffold(&received);
        assert!(code.contains(silence), "{backend:?}\n{code}");
        assert!(
            !code.contains(refusal) && !code.contains(comparison),
            "{backend:?}\n{code}"
        );
    }
}

#[test]
fn a_reply_on_another_channel_is_reported() {
    let payload = json!({ "type": "string" });
    let mut source = document(
        "ws",
        &json!({ "answers": channel("/answers", &payload), "asks": channel("/asks", &payload) }),
    );
    source["operations"] = json!({
        "onAnswer": { "action": "receive", "channel": { "$ref": "#/channels/answers" } },
        "onAsk": {
            "action": "receive",
            "channel": { "$ref": "#/channels/asks" },
            "reply": { "channel": { "$ref": "#/channels/answers" } }
        }
    });
    for backend in Backend::ALL {
        assert_eq!(
            messages(&project(backend, &source.to_string())),
            ["the operation `onAsk` replies on the channel `answers`; the generated code does not send the reply"],
            "{backend:?}"
        );
    }
}

#[test]
fn the_direction_of_a_message_follows_the_operations() {
    let mut source = document(
        "ws",
        &json!({ "chat": { "address": "/chat", "messages": {
            "ask": { "payload": { "type": "string", "examples": ["how?"] } },
            "answer": { "payload": { "type": "integer" } }
        } } }),
    );
    source["operations"] = json!({
        "onAsk": {
            "action": "receive",
            "channel": { "$ref": "#/channels/chat" },
            "messages": [{ "$ref": "#/channels/chat/messages/ask" }],
            "reply": { "messages": [{ "$ref": "#/channels/chat/messages/answer" }] }
        }
    });
    let rust = project(Backend::Rust, &source.to_string());
    let routes = file(&rust, "routes");
    assert!(
        routes.contains("pub enum ChatMessage {\n    Answer(Value),\n}"),
        "{routes}"
    );
    assert!(routes.contains("/// - `ask`\n"), "{routes}");
    assert!(file(&rust, "tests").contains(r#".send_text("\"how?\"")"#));
}

#[test]
fn a_channel_that_a_handler_cannot_serve_has_no_code() {
    let mut push = document("ws", &json!({ "feed": channel("/feed", &json!({ "type": "string" })) }));
    push["operations"] = json!({
        "publish": { "action": "send", "channel": { "$ref": "#/channels/feed" } }
    });
    let mut secured = document("ws", &json!({ "feed": channel("/feed", &json!({ "type": "string" })) }));
    secured["servers"]["main"]["security"] = json!([{ "type": "http", "scheme": "bearer" }]);
    for (source, reason) in [
        (
            push,
            "a handler can only answer a message, and the application receives none",
        ),
        (secured, "a handler cannot check its security requirements"),
    ] {
        let source = source.to_string();
        let rust = project(Backend::Rust, &source);
        assert!(
            !file(&rust, "routes").contains("\"/feed\""),
            "{}",
            file(&rust, "routes")
        );
        assert_eq!(
            messages(&rust),
            [format!("no code is generated for this channel: {reason}")]
        );
        // A handler of the other languages sees the request and sends at any time.
        let python = project(Backend::Python(PythonModels::Dataclass), &source);
        assert!(file(&python, "routes").contains("app.websocket(\"/feed\")"));
    }
}

#[test]
fn the_security_of_a_subscription_protects_the_events() {
    let mut source = document(
        "https",
        &json!({ "feed": channel("/feed", &json!({ "type": "string" })) }),
    );
    source["operations"] = json!({
        "publish": { "action": "send", "channel": { "$ref": "#/channels/feed" } },
        "subscribe": { "action": "receive", "channel": { "$ref": "#/channels/feed" } }
    });
    let open = project(Backend::Rust, &source.to_string());
    assert!(file(&open, "routes").contains("\"/feed\""));

    source["operations"]["subscribe"]["security"] = json!([{ "type": "http", "scheme": "bearer" }]);
    let secured = project(Backend::Rust, &source.to_string());
    let routes = file(&secured, "routes");
    assert!(!routes.contains("\"/feed\""), "{routes}");
    assert!(
        messages(&secured)
            .contains(&"no code is generated for this channel: a handler cannot check its security requirements"),
        "{:?}",
        secured.diagnostics
    );
}

#[test]
fn an_unchecked_requirement_is_reported() {
    let mut source = document(
        "https",
        &json!({ "feed": channel("/feed", &json!({ "type": "string" })) }),
    );
    source["servers"]["main"]["security"] = json!([{ "type": "http", "scheme": "bearer" }]);
    let ruby = project(Backend::Ruby, &source.to_string());
    assert_eq!(
        messages(&ruby),
        ["the security requirements of this channel are not checked; its handler has to do it"]
    );
}

#[test]
fn channels_with_one_route_are_registered_once() {
    let payload = json!({ "type": "string" });
    let source = document(
        "ws",
        &json!({ "a": channel("/rooms/{id}", &payload), "b": channel("/rooms/{name}", &payload) }),
    );
    let rust = project(Backend::Rust, &source.to_string());
    assert_eq!(file(&rust, "routes").matches("app.websocket_with_schemas(").count(), 1);
    assert!(messages(&rust).contains(&"no code is generated for this channel: another channel has the same address"));
}

#[test]
fn channels_with_one_route_are_refused_together() {
    const OWN: &str = "no code is generated for this channel: a handler cannot check its security requirements";
    const OTHER: &str = "no code is generated for this channel: a handler cannot check the security requirements \
                         of another channel with the same address";
    let payload = json!({ "type": "string" });
    let mut open = document(
        "ws",
        &json!({
            "a": channel("/rooms/{id}", &payload),
            "b": channel("/rooms/{name}", &payload),
            "c": channel("/lobby", &payload)
        }),
    );
    open["operations"] = json!({
        "onA": { "action": "receive", "channel": { "$ref": "#/channels/a" } },
        "onB": { "action": "receive", "channel": { "$ref": "#/channels/b" } },
        "onC": { "action": "receive", "channel": { "$ref": "#/channels/c" } }
    });
    // The result does not depend on which of the channels comes first.
    for (secured, expected) in [("onA", [OWN, OTHER]), ("onB", [OTHER, OWN])] {
        let mut source = open.clone();
        source["operations"][secured]["security"] = json!([{ "type": "http", "scheme": "bearer" }]);
        let rust = project(Backend::Rust, &source.to_string());
        let routes = file(&rust, "routes");
        assert!(!routes.contains("\"/rooms/"), "{secured}\n{routes}");
        assert!(routes.contains("\"/lobby\""), "{secured}\n{routes}");
        let refusals: Vec<_> = messages(&rust)
            .into_iter()
            .filter(|message| message.starts_with("no code is generated"))
            .collect();
        assert_eq!(refusals, expected, "{secured}");
    }
}

#[test]
fn a_channel_without_a_sample_has_no_test() {
    let source = document(
        "ws",
        &json!({ "codes": channel("/codes", &json!({ "type": "string", "pattern": "^(?!a).*$" })) }),
    );
    for backend in Backend::ALL {
        let project = project(backend, &source.to_string());
        let tests = scaffold(&project);
        assert!(
            tests.contains("No value was found for a message or a parameter of `/codes`"),
            "{tests}"
        );
    }
}

#[test]
fn an_event_has_the_name_that_its_message_declares() {
    let source = document(
        "https",
        &json!({ "ticks": { "address": "/ticks", "messages": {
            "tick": { "name": "tick.v1", "payload": { "type": "integer" } },
            "end": { "payload": { "type": "boolean" } }
        } } }),
    );
    let rust = project(Backend::Rust, &source.to_string());
    let routes = file(&rust, "routes");
    assert!(
        routes.contains("TicksMessage::Tick(_) => SseEvent::with_type(\"tick.v1\", data).ok(),"),
        "{routes}"
    );
    assert!(
        routes.contains("TicksMessage::End(_) => SseEvent::new(data),"),
        "{routes}"
    );
}

#[test]
fn output_does_not_depend_on_the_run() {
    for (name, _) in SPECS {
        let source = spec(name);
        let files = |backend| -> BTreeMap<_, _> {
            let files = project(backend, &source).files;
            files.into_iter().map(|file| (file.name, file.code)).collect()
        };
        for backend in Backend::ALL {
            assert_eq!(files(backend), files(backend), "{backend:?}");
        }
    }
}
