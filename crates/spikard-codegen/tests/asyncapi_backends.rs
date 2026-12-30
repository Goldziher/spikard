//! The files each back end generates for the channels of an `AsyncAPI` document.
//!
//! `matrix_snapshots` compares the whole files with their snapshots.

#![allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]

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
        .map_or_else(|| panic!("no file {name}"), |file| file.code.as_str())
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
                    "(&mut self, socket: &WebSocketSender, message: Value) -> impl Future",
                    "WebSocketRoute::new(",
                    "#[tokio::test]",
                ),
                (Backend::Rust, false) => (
                    "fn next_event(&mut self) -> impl Future",
                    "SseRoute::new(",
                    "#[tokio::test]",
                ),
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
            "the Rust generator does not support a channel on which the application only sends",
        ),
        (
            secured,
            "the Rust generator does not support a channel with security requirements",
        ),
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
        messages(&secured).contains(
            &"no code is generated for this channel: the Rust generator does not support a channel with security \
                  requirements"
        ),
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

/// A document whose channels `a` and `b` have these addresses, and `c` one of its own. The application
/// receives the messages of all of them with the operations `onA`, `onB` and `onC`.
fn neighbours(a: &str, b: &str) -> Value {
    let payload = json!({ "type": "string" });
    let mut source = document(
        "ws",
        &json!({ "a": channel(a, &payload), "b": channel(b, &payload), "c": channel("/lobby", &payload) }),
    );
    source["operations"] = json!({
        "onA": { "action": "receive", "channel": { "$ref": "#/channels/a" } },
        "onB": { "action": "receive", "channel": { "$ref": "#/channels/b" } },
        "onC": { "action": "receive", "channel": { "$ref": "#/channels/c" } }
    });
    source
}

fn protect(source: &mut Value, operation: &str, scheme: &str) {
    source["operations"][operation]["security"] = json!([{ "type": "http", "scheme": scheme }]);
}

/// The messages about the channel `id` that contain `part`.
fn about<'a>(project: &'a Project, id: &str, part: &str) -> Vec<&'a str> {
    let pointer = format!("/channels/{id}");
    project
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.pointer == pointer && diagnostic.message.contains(part))
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

const REFUSED: &str = "no code is generated for this channel: ";
const OWN_SECURITY: &str = "the Rust generator does not support a channel with security requirements";
const SHARED_SECURITY: &str =
    "the Rust generator does not support the security requirements of another channel with the same address";
const DIFFERENT_SECURITY: &str = "another channel with the same address has other security requirements";
const OVERLAPPING_SECURITY: &str =
    "the Rust generator does not support the security requirements of a channel with an overlapping address";
const SHARED_OVERLAPPING_SECURITY: &str = "another channel with the same address overlaps a channel whose security \
     requirements the Rust generator does not support";

#[test]
fn channels_with_one_route_are_registered_once() {
    let open = neighbours("/rooms/{id}", "/rooms/{name}");
    let mut secured = open.clone();
    protect(&mut secured, "onA", "bearer");
    protect(&mut secured, "onB", "bearer");
    for backend in Backend::ALL {
        for (source, is_served) in [(&open, true), (&secured, backend != Backend::Rust)] {
            let project = project(backend, &source.to_string());
            let routes = file(&project, "routes");
            assert_eq!(routes.contains("\"/rooms/{id}\""), is_served, "{backend:?}\n{routes}");
            assert!(!routes.contains("\"/rooms/{name}\""), "{backend:?}\n{routes}");
            if is_served {
                assert!(about(&project, "a", REFUSED).is_empty(), "{backend:?}");
                assert_eq!(
                    about(&project, "b", REFUSED),
                    [format!("{REFUSED}another channel has the same address")],
                    "{backend:?}"
                );
            }
        }
    }
}

#[test]
fn channels_with_one_route_are_refused_together() {
    let open = neighbours("/rooms/{id}", "/rooms/{name}");
    for backend in Backend::ALL {
        let (own, shared) = if backend == Backend::Rust {
            (OWN_SECURITY, SHARED_SECURITY)
        } else {
            (DIFFERENT_SECURITY, DIFFERENT_SECURITY)
        };
        // The result does not depend on which of the channels comes first.
        for (operation, secured, other) in [("onA", "a", "b"), ("onB", "b", "a")] {
            let mut source = open.clone();
            protect(&mut source, operation, "bearer");
            let project = project(backend, &source.to_string());
            let routes = file(&project, "routes");
            assert!(!routes.contains("\"/rooms/"), "{backend:?} {secured}\n{routes}");
            assert!(routes.contains("\"/lobby\""), "{backend:?} {secured}\n{routes}");
            assert_eq!(
                about(&project, secured, REFUSED),
                [format!("{REFUSED}{own}")],
                "{backend:?}"
            );
            assert_eq!(
                about(&project, other, REFUSED),
                [format!("{REFUSED}{shared}")],
                "{backend:?}"
            );
            assert!(about(&project, "c", REFUSED).is_empty(), "{backend:?}");
        }
    }
}

#[test]
fn channels_with_one_route_and_different_schemes_are_refused() {
    let mut source = neighbours("/rooms/{id}", "/rooms/{name}");
    protect(&mut source, "onA", "bearer");
    protect(&mut source, "onB", "basic");
    for backend in Backend::ALL {
        let reasons = if backend == Backend::Rust {
            format!("{REFUSED}{OWN_SECURITY}; {SHARED_SECURITY}")
        } else {
            format!("{REFUSED}{DIFFERENT_SECURITY}")
        };
        let project = project(backend, &source.to_string());
        let routes = file(&project, "routes");
        assert!(!routes.contains("\"/rooms/"), "{backend:?}\n{routes}");
        for id in ["a", "b"] {
            assert_eq!(about(&project, id, REFUSED), [reasons.as_str()], "{backend:?} {id}");
        }
    }
}

#[test]
fn a_refused_channel_names_all_reasons() {
    let open = neighbours("/rooms/{id}", "/rooms/{name}");
    for backend in Backend::ALL {
        let (own, shared) = if backend == Backend::Rust {
            (OWN_SECURITY, SHARED_SECURITY)
        } else {
            (DIFFERENT_SECURITY, DIFFERENT_SECURITY)
        };
        for (operation, empty, other) in [("onA", "a", "b"), ("onB", "b", "a")] {
            let mut source = open.clone();
            source["channels"][empty]["messages"] = json!({});
            let unsecured = project(backend, &source.to_string());
            assert_eq!(
                about(&unsecured, other, REFUSED),
                [format!(
                    "{REFUSED}another channel with the same address has no message that the application sends or receives"
                )],
                "{backend:?}"
            );

            protect(&mut source, operation, "bearer");
            let project = project(backend, &source.to_string());
            let routes = file(&project, "routes");
            assert!(!routes.contains("\"/rooms/"), "{backend:?} {empty}\n{routes}");
            assert_eq!(
                about(&project, empty, REFUSED),
                [format!(
                    "{REFUSED}it has no message that the application sends or receives; {own}"
                )],
                "{backend:?}"
            );
            assert_eq!(
                about(&project, other, REFUSED),
                [format!(
                    "{REFUSED}another channel with the same address has no message that the application sends or \
                     receives; {shared}"
                )],
                "{backend:?}"
            );
        }
    }
}

#[test]
fn a_channel_that_only_sends_shares_its_refusal() {
    for (operation, sending, other) in [("onA", "a", "b"), ("onB", "b", "a")] {
        let mut source = neighbours("/rooms/{id}", "/rooms/{name}");
        source["operations"][operation]["action"] = json!("send");
        let rust = project(Backend::Rust, &source.to_string());
        let routes = file(&rust, "routes");
        assert!(!routes.contains("\"/rooms/"), "{sending}\n{routes}");
        let reason = "the Rust generator does not support a channel on which the application only sends";
        assert_eq!(about(&rust, sending, REFUSED), [format!("{REFUSED}{reason}")]);
        assert_eq!(
            about(&rust, other, REFUSED),
            [format!(
                "{REFUSED}the Rust generator does not support another channel with the same address, on which the \
                 application only sends"
            )]
        );
    }
}

#[test]
fn overlapping_addresses_with_different_security_are_reported() {
    const START: &str = "the address overlaps";
    let template = "/rooms/{id}";
    let fixed = "/rooms/public";
    for backend in Backend::ALL {
        for (a, b) in [(template, fixed), (fixed, template)] {
            for (operation, secured, open) in [("onA", ("a", a), ("b", b)), ("onB", ("b", b), ("a", a))] {
                let mut source = neighbours(a, b);
                protect(&mut source, operation, "bearer");
                let project = project(backend, &source.to_string());
                let effect = if backend == Backend::Rust {
                    "; no code is generated for either"
                } else {
                    "; a request that fits both gets the handler of only one of them"
                };
                for ((id, _), (other, address)) in [(secured, open), (open, secured)] {
                    assert_eq!(
                        about(&project, id, START),
                        [format!(
                            "{START} `{address}` of the channel `{other}`, which has other security requirements{effect}"
                        )],
                        "{backend:?} {id}"
                    );
                }
                let routes = file(&project, "routes");
                let is_served = backend != Backend::Rust;
                for (_, address) in [secured, open] {
                    let route = format!("\"{address}\"");
                    assert_eq!(routes.contains(&route), is_served, "{backend:?} {address}\n{routes}");
                }
                assert!(routes.contains("\"/lobby\""), "{backend:?}\n{routes}");
                assert!(about(&project, "c", START).is_empty(), "{backend:?}");
            }
        }
    }
}

/// The handler of the open channel would answer requests for the other one, in either order.
#[test]
fn an_open_channel_that_overlaps_an_unchecked_one_has_no_code() {
    for (first, second) in [
        ("/rooms/{id}", "/rooms/public"),
        ("/{kind}/public", "/rooms/{id}"),
        ("/rooms/v{id}", "/rooms/{id}"),
        ("/rooms/{*rest}", "/rooms/public/log"),
    ] {
        for (a, b) in [(first, second), (second, first)] {
            for (operation, secured, open) in [("onA", "a", "b"), ("onB", "b", "a")] {
                let mut source = neighbours(a, b);
                protect(&mut source, operation, "bearer");
                let rust = project(Backend::Rust, &source.to_string());
                let routes = file(&rust, "routes");
                for address in [a, b] {
                    assert!(!routes.contains(&format!("\"{address}\"")), "{address}\n{routes}");
                }
                assert!(routes.contains("\"/lobby\""), "{routes}");
                assert_eq!(about(&rust, secured, REFUSED), [format!("{REFUSED}{OWN_SECURITY}")]);
                assert_eq!(
                    about(&rust, open, REFUSED),
                    [format!("{REFUSED}{OVERLAPPING_SECURITY}")]
                );
                assert!(about(&rust, "c", REFUSED).is_empty());
            }
        }
    }
}

/// `{*rest}` and `{id}` are one route, so the channels are refused together, although only `{*rest}`
/// overlaps `/rooms/public/log`. The reasons tell the two apart.
#[test]
fn channels_with_one_route_share_the_refusal_for_an_overlap() {
    const START: &str = "the address overlaps";
    let catch_all = "/rooms/{*rest}";
    let id = "/rooms/{id}";
    for (a, b, overlapping, sibling) in [(catch_all, id, "a", "b"), (id, catch_all, "b", "a")] {
        let mut source = neighbours(a, b);
        source["channels"]["c"]["address"] = json!("/rooms/public/log");
        protect(&mut source, "onC", "bearer");
        let rust = project(Backend::Rust, &source.to_string());
        let routes = file(&rust, "routes");
        assert!(!routes.contains("\"/rooms/"), "{routes}");
        for (channel, reason) in [
            (overlapping, OVERLAPPING_SECURITY),
            (sibling, SHARED_OVERLAPPING_SECURITY),
        ] {
            assert_eq!(
                about(&rust, channel, REFUSED),
                [format!("{REFUSED}{reason}")],
                "{channel}"
            );
        }
        let reported = about(&rust, overlapping, START);
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert!(reported[0].contains("of the channel `c`"), "{reported:?}");
        assert!(about(&rust, sibling, START).is_empty());
    }
}

/// An open channel whose address does not fit a request for the secured one keeps its code.
#[test]
fn an_open_channel_without_an_overlap_has_code() {
    for (a, b, operation, open) in [
        ("/rooms/{id}", "/users/{id}", "onA", "/users/{id}"),
        ("/rooms/{id}", "/users/{id}", "onB", "/rooms/{id}"),
        ("/rooms/{id}", "/rooms/public/log", "onA", "/rooms/public/log"),
        ("/rooms/{id}", "/rooms/public/log", "onB", "/rooms/{id}"),
    ] {
        let mut source = neighbours(a, b);
        protect(&mut source, operation, "bearer");
        let rust = project(Backend::Rust, &source.to_string());
        let routes = file(&rust, "routes");
        assert!(routes.contains(&format!("\"{open}\"")), "{open}\n{routes}");
    }
}

#[test]
fn overlapping_addresses_with_the_same_security_are_not_reported() {
    let open = neighbours("/rooms/{id}", "/rooms/public");
    let mut secured = open.clone();
    protect(&mut secured, "onA", "bearer");
    protect(&mut secured, "onB", "bearer");
    for backend in Backend::ALL {
        for source in [&open, &secured] {
            let project = project(backend, &source.to_string());
            for id in ["a", "b"] {
                assert!(about(&project, id, "overlaps").is_empty(), "{backend:?}");
            }
        }
    }
}

/// Give `a` and `b` one operation for each direction, protected with `bearer` where `is_secured` says so
/// for receiving and for sending.
fn both_directions(source: &mut Value, a: [bool; 2], b: [bool; 2]) {
    for (id, name, is_secured) in [("a", "A", a), ("b", "B", b)] {
        for (action, is_secured) in ["receive", "send"].into_iter().zip(is_secured) {
            let key = if action == "receive" {
                format!("on{name}")
            } else {
                format!("send{name}")
            };
            let reference = format!("#/channels/{id}");
            source["operations"][key.as_str()] = json!({ "action": action, "channel": { "$ref": reference } });
            if is_secured {
                protect(source, &key, "bearer");
            }
        }
    }
}

/// Documents in which `a` and `b` name the same scheme but let an anonymous client do different things.
fn different_directions(a: &str, b: &str) -> Vec<Value> {
    let mut documents = Vec::new();
    for (for_a, for_b) in [([true, false], [false, true]), ([false, true], [true, false])] {
        let mut source = neighbours(a, b);
        both_directions(&mut source, for_a, for_b);
        documents.push(source);
    }
    // Only one of the channels has the open operation.
    for (id, operation) in [("a", "sendA"), ("b", "sendB")] {
        let mut source = neighbours(a, b);
        protect(&mut source, "onA", "bearer");
        protect(&mut source, "onB", "bearer");
        let reference = format!("#/channels/{id}");
        source["operations"][operation] = json!({ "action": "send", "channel": { "$ref": reference } });
        documents.push(source);
    }
    documents
}

#[test]
fn security_is_compared_for_each_direction() {
    for backend in Backend::ALL {
        let reasons = if backend == Backend::Rust {
            format!("{REFUSED}{OWN_SECURITY}; {SHARED_SECURITY}")
        } else {
            format!("{REFUSED}{DIFFERENT_SECURITY}")
        };
        for source in different_directions("/rooms/{id}", "/rooms/{name}") {
            let project = project(backend, &source.to_string());
            let routes = file(&project, "routes");
            assert!(!routes.contains("\"/rooms/"), "{backend:?}\n{routes}");
            for id in ["a", "b"] {
                assert_eq!(about(&project, id, REFUSED), [reasons.as_str()], "{backend:?} {id}");
            }
        }
        for (a, b) in [("/rooms/{id}", "/rooms/public"), ("/rooms/public", "/rooms/{id}")] {
            for source in different_directions(a, b) {
                let project = project(backend, &source.to_string());
                // The Rust back end has code for neither of them.
                let expected = usize::from(backend != Backend::Rust);
                for (id, other) in [("a", "b"), ("b", "a")] {
                    let overlap = format!("of the channel `{other}`, which has other security requirements");
                    assert_eq!(about(&project, id, &overlap).len(), expected, "{backend:?} {id}");
                }
            }
        }
    }
}

#[test]
fn the_same_security_is_not_a_difference() {
    let open = neighbours("/rooms/{id}", "/rooms/{name}");
    let mut on_both = open.clone();
    both_directions(&mut on_both, [true, true], [true, true]);
    // `b` only receives, with the requirement that `a` has for both directions.
    let mut on_one = on_both.clone();
    on_one["operations"]
        .as_object_mut()
        .expect("operations")
        .remove("sendB");
    // `a` only receives and `b` only sends.
    let mut apart = open;
    protect(&mut apart, "onA", "bearer");
    protect(&mut apart, "onB", "bearer");
    apart["operations"]["onB"]["action"] = json!("send");
    for backend in Backend::ALL.into_iter().filter(|backend| *backend != Backend::Rust) {
        for source in [&on_both, &on_one, &apart] {
            let project = project(backend, &source.to_string());
            assert!(about(&project, "a", REFUSED).is_empty(), "{backend:?}\n{source}");
            assert_eq!(
                about(&project, "b", REFUSED),
                [format!("{REFUSED}another channel has the same address")],
                "{backend:?}\n{source}"
            );
        }
    }
}

#[test]
fn an_overlap_names_the_first_channel_with_an_address() {
    const START: &str = "the address overlaps";
    for (public, public_operation, first, second) in [("c", "onC", "a", "b"), ("a", "onA", "b", "c")] {
        let mut source = neighbours("/rooms/{x}", "/rooms/{y}");
        source["channels"]["c"]["address"] = json!("/rooms/{z}");
        source["channels"][public]["address"] = json!("/rooms/public");
        protect(&mut source, public_operation, "bearer");
        // Each of the channels has its own refusal and names the other address.
        let rust = project(Backend::Rust, &source.to_string());
        assert!(!file(&rust, "routes").contains("\"/rooms/"));
        for id in [first, second] {
            assert_eq!(
                about(&rust, id, REFUSED),
                [format!("{REFUSED}{OVERLAPPING_SECURITY}")],
                "{id}"
            );
            let of_public = format!("of the channel `{public}`");
            assert_eq!(about(&rust, id, START).len(), 1, "{id}");
            assert_eq!(about(&rust, id, &of_public).len(), 1, "{id}");
        }
        assert_eq!(about(&rust, public, START).len(), 2);
        for backend in Backend::ALL.into_iter().filter(|backend| *backend != Backend::Rust) {
            let project = project(backend, &source.to_string());
            assert_eq!(
                about(&project, second, "")
                    .into_iter()
                    .filter(|message| message.starts_with(REFUSED) || message.starts_with(START))
                    .collect::<Vec<_>>(),
                [format!("{REFUSED}another channel has the same address")],
                "{backend:?}"
            );
            for (id, other) in [(public, first), (first, public)] {
                let reported = about(&project, id, START);
                assert_eq!(reported.len(), 1, "{backend:?} {id} {reported:?}");
                assert!(
                    reported
                        .iter()
                        .all(|message| message.contains(&format!("of the channel `{other}`"))),
                    "{backend:?} {id} {reported:?}"
                );
            }
        }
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
        routes.contains("TicksMessage::End(_) => Some(SseEvent::new(data)),"),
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
